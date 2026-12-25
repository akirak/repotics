//! Structurizr workspace parsing: model elements, views, documentation and decisions.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    io::Read as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, anyhow};
use base64::{
    Engine as _,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{
    document,
    layout::{self, AutomaticLayoutSettings},
    style::{ElementVisual, RelationshipVisual, StyleResolver, ThemeStyles, load_workspace_styles},
};

/// A Structurizr identifier, which JSON may write as a string or number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub String);

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(Self(json_id(&value).unwrap_or_default()))
    }
}

fn json_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn null_as_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Structurizr's comma-separated tag list, accepted as a string or array.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags(pub Vec<String>);

impl<'de> Deserialize<'de> for Tags {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Option::<Value>::deserialize(deserializer)?;
        let mut tags = Vec::new();
        match value {
            Some(Value::String(text)) => {
                for tag in text.split(',') {
                    let tag = tag.trim();
                    if !tag.is_empty() {
                        tags.push(tag.to_string());
                    }
                }
            }
            Some(Value::Array(items)) => {
                for item in items {
                    if let Some(tag) = item.as_str() {
                        let tag = tag.trim();
                        if !tag.is_empty() {
                            tags.push(tag.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(Self(tags))
    }
}

impl Tags {
    pub fn contains(&self, tag: &str) -> bool {
        let tag = tag.trim();
        self.0.iter().any(|value| value == tag)
    }
}

/// One Structurizr workspace document as stored in `workspace.json`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub description: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub last_modified_date: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub model: Model,
    #[serde(default, deserialize_with = "null_as_default")]
    pub views: Views,
    #[serde(default)]
    pub documentation: Option<Documentation>,
}

impl Workspace {
    /// A workspace property as text, if present.
    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.get(key).and_then(Value::as_str)
    }
}

/// The Structurizr model collections.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[serde(default, deserialize_with = "null_as_default")]
    pub people: Vec<RawElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub software_systems: Vec<RawElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployment_nodes: Vec<RawDeploymentNode>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub custom_elements: Vec<RawElement>,
    #[serde(default)]
    pub enterprise: Option<Enterprise>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Enterprise {
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
}

/// A model element as serialized by Structurizr.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawElement {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub technology: Option<String>,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub relationships: Vec<RawRelationship>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub containers: Vec<RawElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub components: Vec<RawElement>,
    #[serde(default)]
    pub documentation: Option<Documentation>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub software_system_id: Id,
    #[serde(default)]
    pub container_id: Id,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDeploymentNode {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub technology: Option<String>,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub relationships: Vec<RawRelationship>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub children: Vec<RawDeploymentNode>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub software_system_instances: Vec<RawElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub container_instances: Vec<RawElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub infrastructure_nodes: Vec<RawElement>,
}

/// A Structurizr relationship in the model.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRelationship {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub technology: Option<String>,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub source_id: Id,
    #[serde(default)]
    pub destination_id: Id,
    #[serde(default)]
    pub linked_relationship_id: Option<Id>,
}

/// Documentation for the workspace or one model element.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Documentation {
    #[serde(default, deserialize_with = "null_as_default")]
    pub sections: Vec<RawSection>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub decisions: Vec<RawDecision>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub images: Vec<Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawSection {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub order: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub content: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDecision {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub content: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub links: Vec<RawDecisionLink>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDecisionLink {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub description: Option<String>,
}

/// All view collections plus their configuration.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Views {
    #[serde(default, deserialize_with = "null_as_default")]
    pub custom_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub system_landscape_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub system_context_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub container_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub component_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub dynamic_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployment_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub filtered_views: Vec<RawView>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub image_views: Vec<RawView>,
    #[serde(default)]
    pub configuration: ViewConfiguration,
    #[serde(default)]
    pub styles: Option<ThemeStyles>,
    #[serde(default)]
    pub themes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewConfiguration {
    #[serde(default)]
    pub styles: Option<ThemeStyles>,
    #[serde(default)]
    pub themes: Option<Vec<String>>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub last_saved_view: Option<String>,
}

/// One Structurizr view before resolution.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawView {
    #[serde(default, deserialize_with = "null_as_default")]
    pub key: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub order: Option<i64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub elements: Vec<RawViewElement>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub relationships: Vec<RawViewRelationship>,
    #[serde(default)]
    pub automatic_layout: Option<Value>,
    #[serde(default)]
    pub software_system_id: Option<Id>,
    #[serde(default)]
    pub container_id: Option<Id>,
    #[serde(default)]
    pub element_id: Option<Id>,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub base_view_key: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_light: Option<String>,
    #[serde(default)]
    pub content_dark: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub mermaid: Option<Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawViewElement {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawViewRelationship {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub order: Option<Value>,
    #[serde(default)]
    pub response: Option<bool>,
    #[serde(default)]
    pub routing: Option<String>,
    #[serde(default)]
    pub position: Option<Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub vertices: Vec<Vertex>,
    #[serde(default)]
    pub tags: Tags,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Vertex {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

/// The nine Structurizr view kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewType {
    Custom,
    SystemLandscape,
    SystemContext,
    Container,
    Component,
    Dynamic,
    Deployment,
    Filtered,
    Image,
}

impl ViewType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::SystemLandscape => "System Landscape",
            Self::SystemContext => "System Context",
            Self::Container => "Container",
            Self::Component => "Component",
            Self::Dynamic => "Dynamic",
            Self::Deployment => "Deployment",
            Self::Filtered => "Filtered",
            Self::Image => "Image",
        }
    }

    fn sort_order(self) -> u8 {
        match self {
            Self::SystemLandscape => 0,
            Self::SystemContext => 1,
            Self::Container => 2,
            Self::Component | Self::Custom => 3,
            Self::Dynamic => 4,
            Self::Deployment => 5,
            Self::Image => 6,
            Self::Filtered => 7,
        }
    }
}

/// What kind of model element this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    Person,
    SoftwareSystem,
    Container,
    Component,
    DeploymentNode,
    SoftwareSystemInstance,
    ContainerInstance,
    InfrastructureNode,
    Custom,
}

impl ElementKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Person => "Person",
            Self::SoftwareSystem => "Software System",
            Self::Container => "Container",
            Self::Component => "Component",
            Self::DeploymentNode => "Deployment Node",
            Self::SoftwareSystemInstance => "Software System Instance",
            Self::ContainerInstance => "Container Instance",
            Self::InfrastructureNode => "Infrastructure Node",
            Self::Custom => "Custom",
        }
    }
}

/// A flattened element in the model index.
#[derive(Debug, Clone)]
pub struct ModelElement {
    pub id: String,
    pub name: String,
    pub description: String,
    pub technology: String,
    pub tags: Vec<String>,
    pub url: Option<String>,
    pub kind: ElementKind,
    pub parent_id: Option<String>,
}

impl ModelElement {
    pub fn has_tag(&self, tag: &str) -> bool {
        let tag = tag.trim();
        self.tags.iter().any(|value| value == tag)
    }

    pub fn tags_text(&self) -> String {
        self.tags.join(", ")
    }
}

/// A flattened relationship in the model index.
#[derive(Debug, Clone)]
pub struct ModelRelationship {
    pub id: String,
    pub description: String,
    pub technology: String,
    pub tags: Vec<String>,
    pub url: Option<String>,
    pub source_id: String,
    pub destination_id: String,
}

impl ModelRelationship {
    pub fn has_tag(&self, tag: &str) -> bool {
        let tag = tag.trim();
        self.tags.iter().any(|value| value == tag)
    }
}

/// Flattened lookup tables for a manifest model tree.
#[derive(Debug, Clone, Default)]
pub struct ModelIndex {
    pub elements: HashMap<String, ModelElement>,
    pub relationships: HashMap<String, ModelRelationship>,
    pub enterprise: Option<String>,
    pub element_order: Vec<String>,
}

impl ModelIndex {
    pub fn build(model: &Model) -> Self {
        let mut index = Self {
            enterprise: model.enterprise.as_ref().map(|value| value.name.clone()),
            ..Self::default()
        };
        for element in &model.custom_elements {
            index.insert_element(element, ElementKind::Custom, None);
        }
        for element in &model.people {
            index.insert_element(element, ElementKind::Person, None);
        }
        for system in &model.software_systems {
            let system_id = system.id.0.clone();
            index.insert_element(system, ElementKind::SoftwareSystem, None);
            for container in &system.containers {
                let container_id = container.id.0.clone();
                index.insert_element(container, ElementKind::Container, Some(system_id.clone()));
                for component in &container.components {
                    index.insert_component_tree(component, Some(container_id.clone()));
                }
            }
        }
        for node in &model.deployment_nodes {
            index.insert_deployment_node(node, None);
        }
        index.element_order = index.elements.keys().cloned().collect();
        index.element_order.sort();
        index
    }

    fn insert_component_tree(&mut self, raw: &RawElement, parent: Option<String>) {
        let id = raw.id.0.clone();
        self.insert_element(raw, ElementKind::Component, parent);
        for child in &raw.components {
            self.insert_component_tree(child, Some(id.clone()));
        }
    }

    fn insert_deployment_node(&mut self, raw: &RawDeploymentNode, parent: Option<String>) {
        let id = raw.id.0.clone();
        let tags = raw.tags.0.clone();
        if !id.is_empty() {
            self.insert_relationships(raw.relationships.clone(), &id);
            self.elements.insert(
                id.clone(),
                ModelElement {
                    id: id.clone(),
                    name: text(&raw.name),
                    description: text(&raw.description),
                    technology: text(&raw.technology),
                    tags,
                    url: raw.url.clone(),
                    kind: ElementKind::DeploymentNode,
                    parent_id: parent,
                },
            );
        }
        for child in &raw.children {
            self.insert_deployment_node(child, (!id.is_empty()).then_some(id.clone()));
        }
        for instance in &raw.software_system_instances {
            let system = self.elements.get(&instance.software_system_id.0).cloned();
            let name = system
                .as_ref()
                .map(|value| value.name.clone())
                .or_else(|| instance.name.clone())
                .or_else(|| instance.id.0.strip_prefix('/').map(str::to_string))
                .unwrap_or_else(|| "Software System".to_string());
            self.insert_instance(
                instance,
                ElementKind::SoftwareSystemInstance,
                name,
                system.as_ref(),
                (!id.is_empty()).then_some(id.clone()),
            );
        }
        for instance in &raw.container_instances {
            let container = self.elements.get(&instance.container_id.0).cloned();
            let name = container
                .as_ref()
                .map(|value| value.name.clone())
                .or_else(|| instance.name.clone())
                .unwrap_or_else(|| "Container".to_string());
            self.insert_instance(
                instance,
                ElementKind::ContainerInstance,
                name,
                container.as_ref(),
                (!id.is_empty()).then_some(id.clone()),
            );
        }
        for infrastructure in &raw.infrastructure_nodes {
            self.insert_element(
                infrastructure,
                ElementKind::InfrastructureNode,
                (!id.is_empty()).then_some(id.clone()),
            );
        }
    }

    fn insert_instance(
        &mut self,
        raw: &RawElement,
        kind: ElementKind,
        name: String,
        source: Option<&ModelElement>,
        parent: Option<String>,
    ) {
        let id = raw.id.0.clone();
        if id.is_empty() {
            return;
        }
        self.insert_relationships(raw.relationships.clone(), &id);
        let description = raw
            .description
            .clone()
            .or_else(|| source.map(|value| value.description.clone()))
            .unwrap_or_default();
        let technology = raw
            .technology
            .clone()
            .or_else(|| source.map(|value| value.technology.clone()))
            .unwrap_or_default();
        let url = raw
            .url
            .clone()
            .or_else(|| source.and_then(|value| value.url.clone()));
        self.elements.insert(
            id.clone(),
            ModelElement {
                id,
                name,
                description,
                technology,
                tags: raw.tags.0.clone(),
                url,
                kind,
                parent_id: parent,
            },
        );
    }

    fn insert_element(&mut self, raw: &RawElement, kind: ElementKind, parent: Option<String>) {
        let id = raw.id.0.clone();
        if id.is_empty() {
            return;
        }
        self.insert_relationships(raw.relationships.clone(), &id);
        self.elements.insert(
            id.clone(),
            ModelElement {
                id,
                name: text(&raw.name),
                description: text(&raw.description),
                technology: text(&raw.technology),
                tags: raw.tags.0.clone(),
                url: raw.url.clone(),
                kind,
                parent_id: parent,
            },
        );
    }

    fn insert_relationships(&mut self, relationships: Vec<RawRelationship>, fallback_source: &str) {
        for relationship in relationships {
            let id = relationship.id.0.clone();
            if id.is_empty() {
                continue;
            }
            let source_id = if relationship.source_id.0.is_empty() {
                fallback_source.to_string()
            } else {
                relationship.source_id.0.clone()
            };
            self.relationships.insert(
                id.clone(),
                ModelRelationship {
                    id,
                    description: text(&relationship.description),
                    technology: text(&relationship.technology),
                    tags: relationship.tags.0,
                    url: relationship.url,
                    source_id,
                    destination_id: relationship.destination_id.0,
                },
            );
        }
    }

    pub fn element(&self, id: &str) -> Option<&ModelElement> {
        self.elements.get(id)
    }

    pub fn relationship(&self, id: &str) -> Option<&ModelRelationship> {
        self.relationships.get(id)
    }
}

fn text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

/// One entry in the view drawer.
#[derive(Debug, Clone)]
pub struct ViewEntry {
    pub key: String,
    pub view_type: ViewType,
    pub collection: &'static str,
    pub index: usize,
    pub order: i64,
    pub title: String,
    pub editable: bool,
    pub raw: RawView,
}

/// A placed element ready for the diagram canvas.
#[derive(Debug, Clone)]
pub struct ResolvedElement {
    pub id: String,
    pub name: String,
    pub description: String,
    pub technology: String,
    pub kind: ElementKind,
    pub tags: Vec<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub visual: ElementVisual,
}

/// A placed edge ready for the diagram canvas.
#[derive(Debug, Clone)]
pub struct ResolvedRelationship {
    pub key: String,
    pub id: String,
    pub description: String,
    pub technology: String,
    pub source_id: String,
    pub destination_id: String,
    pub tags: Vec<String>,
    pub order: Option<u32>,
    pub response: bool,
    pub visual: RelationshipVisual,
}

/// What kind of coordinates a resolved view carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLayout {
    Automatic,
    Stored,
    Unplaced,
}

/// Diagram image content for an image view.
#[derive(Debug, Clone, Default)]
pub struct ImageContent {
    pub content: Option<String>,
    pub content_light: Option<String>,
    pub content_dark: Option<String>,
    pub content_type: Option<String>,
}

/// A view after filtering, styling and layout.
#[derive(Debug, Clone)]
pub struct ResolvedView {
    pub key: String,
    pub view_type: ViewType,
    pub title: String,
    pub description: String,
    pub editable: bool,
    pub elements: Vec<ResolvedElement>,
    pub relationships: Vec<ResolvedRelationship>,
    pub layout: ResolvedLayout,
    pub automatic_layout: AutomaticLayoutSettings,
    pub image: Option<ImageContent>,
}

impl ResolvedView {
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
}

/// A documentation section in a scope.
#[derive(Debug, Clone)]
pub struct DocSection {
    pub key: String,
    pub scope_key: String,
    pub scope_label: String,
    pub title: String,
    pub filename: String,
    pub order: i64,
    pub content: String,
    pub status: Option<String>,
    pub date: Option<String>,
}

/// A decision record in a scope.
#[derive(Debug, Clone)]
pub struct Decision {
    pub key: String,
    pub scope_key: String,
    pub scope_label: String,
    pub number: String,
    pub title: String,
    pub date: String,
    pub status: String,
    pub content: String,
    pub links: Vec<String>,
}

/// A loaded `workspace.json` with parsed model, views, docs and raw JSON.
#[derive(Debug, Clone)]
pub struct LoadedWorkspace {
    pub path: PathBuf,
    pub raw: Value,
    pub workspace: Workspace,
    pub model: ModelIndex,
    pub views: Vec<ViewEntry>,
    pub themes: Vec<ThemeStyles>,
    pub own_styles: ThemeStyles,
    pub mermaid_url: String,
    pub sections: Vec<DocSection>,
    pub decisions: Vec<Decision>,
    pub default_view: Option<String>,
}

impl LoadedWorkspace {
    /// Reads and parses a Structurizr workspace file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("Reading workspace {}", path.display()))?;
        Self::from_text(path, &text)
    }

    /// Parses a workspace document held in memory.
    pub fn from_text(path: PathBuf, text: &str) -> Result<Self> {
        let raw: Value = serde_json::from_str(text)
            .with_context(|| format!("Parsing workspace JSON {}", path.display()))?;
        if !raw.is_object() {
            return Err(anyhow!("Workspace {} is not a JSON object", path.display()));
        }
        let workspace: Workspace = serde_json::from_value(raw.clone())
            .with_context(|| format!("Reading workspace fields in {}", path.display()))?;
        let model = ModelIndex::build(&workspace.model);
        let views = build_view_entries(&workspace, &model);
        let mut sections = Vec::new();
        let mut decisions = Vec::new();
        collect_docs(&workspace, &mut sections, &mut decisions);
        sort_decisions(&mut decisions);

        let theme_urls = workspace
            .views
            .configuration
            .themes
            .clone()
            .or_else(|| workspace.views.themes.clone())
            .unwrap_or_default();
        let own_styles = merge_owned_styles(
            workspace.views.styles.clone(),
            workspace.views.configuration.styles.clone(),
        );
        let (themes, own_styles) = load_workspace_styles(&theme_urls, own_styles, &path);
        let mermaid_url = workspace
            .views
            .configuration
            .properties
            .get("mermaid.url")
            .and_then(Value::as_str)
            .filter(|url| !url.trim().is_empty())
            .unwrap_or("https://mermaid.ink")
            .to_string();

        let default_view = views.first().map(|view| view.key.clone());
        Ok(Self {
            path,
            raw,
            workspace,
            model,
            views,
            themes,
            own_styles,
            mermaid_url,
            sections,
            decisions,
            default_view,
        })
    }

    /// Decodes an image view's Structurizr Mermaid URL for the active color mode.
    pub fn mermaid_source(&self, image: &ImageContent, dark: bool) -> Option<String> {
        let preferred = if dark {
            image.content_dark.as_deref()
        } else {
            image.content_light.as_deref()
        };
        for candidate in [preferred, image.content.as_deref()].into_iter().flatten() {
            if let Some(source) = decode_mermaid(candidate, &self.mermaid_url) {
                return Some(source);
            }
        }
        None
    }

    pub fn view(&self, key: &str) -> Option<&ViewEntry> {
        self.views.iter().find(|view| view.key == key)
    }

    /// Resolves one view for drawing in light or dark mode.
    pub fn resolve_view(&self, key: &str, dark: bool) -> Option<ResolvedView> {
        let entry = self.view(key)?;
        let resolver = StyleResolver::new(self, dark);
        self.resolve_entry(entry, &resolver, 0)
    }

    fn resolve_entry(
        &self,
        entry: &ViewEntry,
        resolver: &StyleResolver,
        depth: usize,
    ) -> Option<ResolvedView> {
        if entry.view_type == ViewType::Filtered {
            if depth > 4 {
                return None;
            }
            let base_key = entry.raw.base_view_key.as_deref()?;
            let base_entry = self.view(base_key)?;
            let base = self.resolve_entry(base_entry, resolver, depth + 1)?;
            return Some(self.filter_view(entry, base));
        }

        let settings = AutomaticLayoutSettings::from_value(entry.raw.automatic_layout.as_ref());
        if entry.view_type == ViewType::Image {
            return Some(ResolvedView {
                key: entry.key.clone(),
                view_type: entry.view_type,
                title: entry.title.clone(),
                description: entry.raw.description.clone().unwrap_or_default(),
                editable: false,
                elements: Vec::new(),
                relationships: Vec::new(),
                layout: ResolvedLayout::Stored,
                automatic_layout: settings,
                image: Some(ImageContent {
                    content: entry.raw.content.clone(),
                    content_light: entry.raw.content_light.clone(),
                    content_dark: entry.raw.content_dark.clone(),
                    content_type: entry.raw.content_type.clone(),
                }),
            });
        }

        let mut elements = Vec::new();
        for placement in &entry.raw.elements {
            let Some(element) = self.model.element(&placement.id.0) else {
                continue;
            };
            let visual = resolver.element(element);
            let (width, height) = node_size(element, &visual.shape);
            elements.push(ResolvedElement {
                id: element.id.clone(),
                name: element.name.clone(),
                description: element.description.clone(),
                technology: element.technology.clone(),
                kind: element.kind,
                tags: element.tags.clone(),
                x: placement.x.unwrap_or(0.0),
                y: placement.y.unwrap_or(0.0),
                width,
                height,
                visual,
            });
        }
        let in_view: std::collections::HashSet<&str> =
            elements.iter().map(|element| element.id.as_str()).collect();

        let mut relationships = Vec::new();
        for (index, placed) in entry.raw.relationships.iter().enumerate() {
            let Some(relationship) = self.model.relationship(&placed.id.0) else {
                continue;
            };
            if !in_view.contains(relationship.source_id.as_str())
                || !in_view.contains(relationship.destination_id.as_str())
            {
                continue;
            }
            let response = entry.view_type == ViewType::Dynamic && placed.response.unwrap_or(false);
            let (source_id, destination_id) = if response {
                (
                    relationship.destination_id.clone(),
                    relationship.source_id.clone(),
                )
            } else {
                (
                    relationship.source_id.clone(),
                    relationship.destination_id.clone(),
                )
            };
            let description = placed
                .description
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| relationship.description.clone());
            let visual = resolver.relationship(relationship);
            relationships.push(ResolvedRelationship {
                key: format!("{}:{}", relationship.id, index),
                id: relationship.id.clone(),
                description,
                technology: relationship.technology.clone(),
                source_id,
                destination_id,
                tags: relationship.tags.clone(),
                order: placed.order.as_ref().and_then(value_as_u32),
                response,
                visual,
            });
        }

        let layout = layout::arrange(&mut elements, &relationships, &settings);
        let editable = !matches!(entry.view_type, ViewType::Image | ViewType::Filtered)
            && !is_truthy_automatic(entry.raw.automatic_layout.as_ref());
        Some(ResolvedView {
            key: entry.key.clone(),
            view_type: entry.view_type,
            title: entry.title.clone(),
            description: entry.raw.description.clone().unwrap_or_default(),
            editable,
            elements,
            relationships,
            layout,
            automatic_layout: settings,
            image: None,
        })
    }

    fn filter_view(&self, entry: &ViewEntry, base: ResolvedView) -> ResolvedView {
        let mode_include = entry
            .raw
            .mode
            .as_deref()
            .is_some_and(|mode| mode.eq_ignore_ascii_case("Include"));
        let tags: Vec<String> = entry.raw.tags.0.clone();
        let passes = |carried: &[String]| {
            let matched = tags
                .iter()
                .any(|wanted| carried.iter().any(|tag| tag == wanted));
            if mode_include { matched } else { !matched }
        };
        let elements: Vec<ResolvedElement> = base
            .elements
            .into_iter()
            .filter(|element| passes(&element.tags))
            .collect();
        let ids: std::collections::HashSet<String> =
            elements.iter().map(|element| element.id.clone()).collect();
        let relationships: Vec<ResolvedRelationship> = base
            .relationships
            .into_iter()
            .filter(|relationship| {
                passes(&relationship.tags)
                    && ids.contains(&relationship.source_id)
                    && ids.contains(&relationship.destination_id)
            })
            .collect();
        ResolvedView {
            key: entry.key.clone(),
            view_type: entry.view_type,
            title: entry.title.clone(),
            description: entry.raw.description.clone().unwrap_or_default(),
            editable: false,
            elements,
            relationships,
            layout: base.layout,
            automatic_layout: base.automatic_layout,
            image: None,
        }
    }

    /// Writes moved node positions back into the raw JSON and the loaded view.
    pub fn apply_layout(
        &mut self,
        view_key: &str,
        positions: &HashMap<String, (f64, f64)>,
    ) -> Result<()> {
        let Some(entry) = self.view(view_key).cloned() else {
            return Err(anyhow!("Unknown view {view_key}"));
        };
        if !entry.editable {
            return Err(anyhow!("View {view_key} has no stored layout to save"));
        }

        let pointer = format!("/views/{}/{}", entry.collection, entry.index);
        let view_value = self
            .raw
            .pointer_mut(&pointer)
            .ok_or_else(|| anyhow!("View {view_key} missing at {pointer}"))?;
        let object = view_value
            .as_object_mut()
            .ok_or_else(|| anyhow!("View {view_key} is not an object"))?;
        if let Some(elements) = object.get_mut("elements").and_then(Value::as_array_mut) {
            for element in elements {
                let Some(id) = element.get("id").and_then(json_id) else {
                    continue;
                };
                if let Some((x, y)) = positions.get(&id)
                    && let Some(map) = element.as_object_mut()
                {
                    map.insert("x".into(), coord(*x));
                    map.insert("y".into(), coord(*y));
                }
            }
        }
        if let Some(views) = self.raw.get_mut("views").and_then(Value::as_object_mut) {
            let configuration = views
                .entry("configuration")
                .or_insert_with(|| Value::Object(serde_json::Map::new()));
            if let Some(configuration) = configuration.as_object_mut() {
                configuration.insert("lastSavedView".into(), Value::String(view_key.to_string()));
            }
        }

        if let Some(live) = self.views.iter_mut().find(|view| view.key == view_key) {
            for placement in &mut live.raw.elements {
                if let Some((x, y)) = positions.get(&placement.id.0) {
                    placement.x = Some(x.round());
                    placement.y = Some(y.round());
                }
            }
        }

        let text = serde_json::to_string_pretty(&self.raw)?;
        std::fs::write(&self.path, format!("{text}\n"))
            .with_context(|| format!("Writing workspace {}", self.path.display()))?;
        Ok(())
    }

    /// Selected decisions in one scope by their unsuffixed Structurizr id.
    pub fn decision_in_scope(&self, scope_key: &str, number: &str) -> Option<&Decision> {
        self.decisions
            .iter()
            .find(|decision| decision.scope_key == scope_key && decision.number == number)
    }

    /// Selected decisions by any matching id, falling back across scopes.
    pub fn decision_by_number(&self, number: &str) -> Option<&Decision> {
        self.decisions
            .iter()
            .find(|decision| decision.number == number)
    }
}

fn coord(value: f64) -> Value {
    Value::Number(serde_json::Number::from(value.round() as i64))
}

fn is_truthy_automatic(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(value)) => *value,
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

fn node_size(element: &ModelElement, shape: &str) -> (f64, f64) {
    let chars = element.name.chars().count().max(1) as f64;
    let base = (chars * 7.6 + 56.0).clamp(196.0, 360.0);
    let width = if shape == "Person" || shape == "Robot" {
        base.clamp(180.0, 280.0)
    } else {
        base
    };
    let has_description = !element.description.trim().is_empty();
    let height = if has_description { 108.0 } else { 84.0 };
    (width, height)
}

fn build_view_entries(workspace: &Workspace, model: &ModelIndex) -> Vec<ViewEntry> {
    let views = &workspace.views;
    let collections: [(&'static str, ViewType, &Vec<RawView>); 9] = [
        ("customViews", ViewType::Custom, &views.custom_views),
        (
            "systemLandscapeViews",
            ViewType::SystemLandscape,
            &views.system_landscape_views,
        ),
        (
            "systemContextViews",
            ViewType::SystemContext,
            &views.system_context_views,
        ),
        (
            "containerViews",
            ViewType::Container,
            &views.container_views,
        ),
        (
            "componentViews",
            ViewType::Component,
            &views.component_views,
        ),
        ("dynamicViews", ViewType::Dynamic, &views.dynamic_views),
        (
            "deploymentViews",
            ViewType::Deployment,
            &views.deployment_views,
        ),
        ("filteredViews", ViewType::Filtered, &views.filtered_views),
        ("imageViews", ViewType::Image, &views.image_views),
    ];
    let mut entries = Vec::new();
    for (collection, view_type, list) in collections {
        for (index, raw) in list.iter().enumerate() {
            let view_type = if view_type == ViewType::Image && raw.mermaid.is_some() {
                ViewType::Image
            } else {
                view_type
            };
            let order = raw.order.unwrap_or((index + 1) as i64);
            entries.push(ViewEntry {
                key: raw.key.clone(),
                view_type,
                collection,
                index,
                order,
                title: String::new(),
                editable: false,
                raw: raw.clone(),
            });
        }
    }
    entries.sort_by_key(|entry| (entry.order, entry.view_type.sort_order(), entry.key.clone()));
    let raw_by_key: HashMap<String, RawView> = entries
        .iter()
        .map(|entry| (entry.key.clone(), entry.raw.clone()))
        .collect();
    for entry in &mut entries {
        entry.title = view_title(entry, &raw_by_key, model, 0);
        entry.editable = !matches!(entry.view_type, ViewType::Image | ViewType::Filtered)
            && !is_truthy_automatic(entry.raw.automatic_layout.as_ref());
    }
    entries
}

fn view_title(
    entry: &ViewEntry,
    raw_by_key: &HashMap<String, RawView>,
    model: &ModelIndex,
    depth: usize,
) -> String {
    if let Some(title) = entry
        .raw
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return title.to_string();
    }
    if entry.view_type == ViewType::Filtered
        && depth < 4
        && let Some(base_key) = entry.raw.base_view_key.as_deref()
        && let Some(base_raw) = raw_by_key.get(base_key)
    {
        let base_entry = ViewEntry {
            key: base_raw.key.clone(),
            view_type: infer_view_type(base_raw),
            collection: "",
            index: 0,
            order: 0,
            title: String::new(),
            editable: false,
            raw: base_raw.clone(),
        };
        let title = view_title(&base_entry, raw_by_key, model, depth + 1);
        if !title.is_empty() {
            return title;
        }
    }
    if let Some(name) = entry
        .raw
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        return name.to_string();
    }
    let element_name = |id: &Option<Id>| {
        id.as_ref()
            .and_then(|id| model.element(&id.0))
            .map(|element| element.name.replace("\\n", " "))
    };
    match entry.view_type {
        ViewType::SystemLandscape => match &model.enterprise {
            Some(name) if !name.is_empty() => format!("System Landscape View: {name}"),
            _ => "System Landscape View".to_string(),
        },
        ViewType::SystemContext => format_text(
            "System Context View",
            element_name(&entry.raw.software_system_id),
        ),
        ViewType::Container => format_text(
            "Container View",
            element_name(&entry.raw.software_system_id),
        ),
        ViewType::Component => format_text("Component View", element_name(&entry.raw.container_id)),
        ViewType::Dynamic => format_text("Dynamic View", element_name(&entry.raw.element_id)),
        ViewType::Deployment => {
            let system = element_name(&entry.raw.software_system_id);
            let environment = entry
                .raw
                .environment
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "Default".to_string());
            match system {
                Some(system) => format!("Deployment View: {system} - {environment}"),
                None => format!("Deployment View: {environment}"),
            }
        }
        ViewType::Image => format!("Image View: {}", entry.key),
        ViewType::Custom => format!("Custom View: {}", entry.key),
        ViewType::Filtered => entry.key.clone(),
    }
}

fn format_text(prefix: &str, subject: Option<String>) -> String {
    match subject {
        Some(subject) => format!("{prefix}: {subject}"),
        None => prefix.to_string(),
    }
}

fn infer_view_type(raw: &RawView) -> ViewType {
    if raw.base_view_key.is_some() {
        ViewType::Filtered
    } else if raw.software_system_id.is_some() && raw.environment.is_some() {
        ViewType::Deployment
    } else if raw.software_system_id.is_some() {
        ViewType::Container
    } else {
        ViewType::SystemContext
    }
}

fn merge_owned_styles(top: Option<ThemeStyles>, configuration: Option<ThemeStyles>) -> ThemeStyles {
    let mut merged = ThemeStyles::default();
    for set in [configuration, top].into_iter().flatten() {
        merged.elements.extend(set.elements);
        merged.relationships.extend(set.relationships);
    }
    merged
}

fn collect_docs(
    workspace: &Workspace,
    sections: &mut Vec<DocSection>,
    decisions: &mut Vec<Decision>,
) {
    let workspace_label = if workspace.name.trim().is_empty() {
        "Workspace".to_string()
    } else {
        workspace.name.clone()
    };
    if let Some(docs) = &workspace.documentation {
        append_docs("workspace", &workspace_label, docs, sections, decisions);
    }
    for system in &workspace.model.software_systems {
        collect_element_docs(system, sections, decisions);
    }
}

fn collect_element_docs(
    element: &RawElement,
    sections: &mut Vec<DocSection>,
    decisions: &mut Vec<Decision>,
) {
    if let Some(docs) = &element.documentation {
        let label = text(&element.name);
        append_docs(
            &format!("element:{}", element.id.0),
            &label,
            docs,
            sections,
            decisions,
        );
    }
    for child in element.containers.iter().chain(element.components.iter()) {
        collect_element_docs(child, sections, decisions);
    }
}

fn append_docs(
    scope_key: &str,
    scope_label: &str,
    docs: &Documentation,
    sections: &mut Vec<DocSection>,
    decisions: &mut Vec<Decision>,
) {
    let mut local: Vec<(i64, usize, DocSection)> = docs
        .sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            let filename = section
                .filename
                .clone()
                .unwrap_or_else(|| format!("section-{}.md", index + 1));
            let parsed =
                document::parse_document(&section.content, section.title.as_deref(), &filename);
            let order = section.order.unwrap_or((index + 1) as i64);
            (
                order,
                index,
                DocSection {
                    key: format!("{scope_key}:section:{}", index),
                    scope_key: scope_key.to_string(),
                    scope_label: scope_label.to_string(),
                    title: parsed.title,
                    filename,
                    order,
                    content: parsed.body,
                    status: nonempty(parsed.front_matter.status.as_deref()),
                    date: nonempty(parsed.front_matter.date.as_deref()),
                },
            )
        })
        .collect();
    local.sort_by_key(|(order, index, _)| (*order, *index));
    sections.extend(local.into_iter().map(|(_, _, section)| section));

    for decision in &docs.decisions {
        let (preview, _) = document::parse_front_matter(&decision.content);
        let number = nonempty(Some(decision.id.0.as_str()))
            .or_else(|| nonempty(preview.adr.as_deref()))
            .unwrap_or_default();
        let fallback = if number.trim().is_empty() {
            "ADR".to_string()
        } else {
            format!("ADR {number}")
        };
        let parsed =
            document::parse_document(&decision.content, decision.title.as_deref(), &fallback);
        decisions.push(Decision {
            key: format!("{scope_key}:{}", number),
            scope_key: scope_key.to_string(),
            scope_label: scope_label.to_string(),
            number,
            title: parsed.title,
            date: nonempty(decision.date.as_deref())
                .or_else(|| nonempty(parsed.front_matter.date.as_deref()))
                .unwrap_or_default(),
            status: nonempty(decision.status.as_deref())
                .or_else(|| nonempty(parsed.front_matter.status.as_deref()))
                .unwrap_or_default(),
            content: parsed.body,
            links: decision
                .links
                .iter()
                .map(|link| link.id.0.clone())
                .collect(),
        });
    }
}

fn nonempty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn sort_decisions(decisions: &mut [Decision]) {
    decisions.sort_by(|a, b| {
        let date = b.date.cmp(&a.date);
        if date != std::cmp::Ordering::Equal {
            return date;
        }
        numeric_id(&b.number)
            .cmp(&numeric_id(&a.number))
            .then_with(|| b.number.cmp(&a.number))
            .then_with(|| a.key.cmp(&b.key))
    });
}

fn numeric_id(value: &str) -> (u8, u64) {
    match value.parse::<u64>() {
        Ok(number) => (0, number),
        Err(_) => (1, 0),
    }
}

fn value_as_u32(value: &Value) -> Option<u32> {
    match value {
        Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(text) => text.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn decode_mermaid(value: &str, mermaid_url: &str) -> Option<String> {
    let base = mermaid_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return None;
    }
    let prefix = [format!("{base}/svg/"), format!("{base}/img/")]
        .into_iter()
        .find(|prefix| value.starts_with(prefix))?;
    let encoded = value[prefix.len()..].split(['?', '#']).next().unwrap_or("");
    if encoded.is_empty() {
        return None;
    }
    let text = if let Some(pako) = encoded.strip_prefix("pako:") {
        let bytes = URL_SAFE_NO_PAD
            .decode(pako)
            .or_else(|_| URL_SAFE.decode(pako))
            .ok()?;
        let mut decoded = String::new();
        ZlibDecoder::new(bytes.as_slice())
            .read_to_string(&mut decoded)
            .ok()?;
        decoded
    } else {
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .or_else(|_| URL_SAFE.decode(encoded))
            .ok()?;
        String::from_utf8(bytes).ok()?
    };
    if text.trim().is_empty() || text.contains('\u{fffd}') {
        return None;
    }
    mermaid_from_template(&text)
}

fn mermaid_from_template(text: &str) -> Option<String> {
    const START: &str = "{ \"code\":\"";
    const END: &str = "\", \"mermaid\":{\"theme\":\"default\"}}";
    let trimmed = text.trim();
    if let Some(inner) = trimmed
        .strip_prefix(START)
        .and_then(|inner| inner.strip_suffix(END))
    {
        let source = inner.replace("\\n", "\n").replace("\\\"", "\"");
        return (!source.trim().is_empty()).then_some(source);
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    let source = value.get("code")?.as_str()?;
    (!source.trim().is_empty()).then(|| source.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r##"{
        "name": "Example",
        "model": {
            "people": [{
                "id": "1", "name": "Alice", "tags": "Element,Person",
                "relationships": [{"id":"10","description":"Uses","sourceId":"1","destinationId":"2"}]
            }],
            "softwareSystems": [{
                "id": "2", "name": "Shop", "tags": "Element,Software System",
                "containers": [{
                    "id": "3", "name": "API", "tags": "Element,Container",
                    "components": [{"id":"4","name":"Router","tags":"Element,Component"}]
                }]
            }]
        },
        "views": {
            "systemContextViews": [{
                "key": "Context", "description": "Context view",
                "elements": [{"id":"1","x":0,"y":0},{"id":"2","x":0,"y":0}],
                "relationships": [{"id":"10"}]
            }],
            "containerViews": [{
                "key": "Containers", "softwareSystemId": "2",
                "elements": [{"id":"1","x":100,"y":100},{"id":"3","x":500,"y":100}],
                "relationships": []
            }]
        },
        "documentation": {
            "sections": [{"filename":"01-intro.md","order":1,"content":"# Intro\n\nHello."}],
            "decisions": [{"id":"1","title":"Use rust","status":"Accepted","date":"2026-01-02T00:00:00Z","content":"# 1. Use rust"}]
        }
    }"##;

    #[test]
    fn parses_model_hierarchy_and_docs() {
        let loaded = LoadedWorkspace::from_text(PathBuf::from("workspace.json"), MINIMAL).unwrap();
        assert_eq!(
            loaded.model.element("4").unwrap().kind,
            ElementKind::Component
        );
        assert_eq!(loaded.model.relationship("10").unwrap().destination_id, "2");
        assert_eq!(loaded.sections[0].title, "Intro");
        assert_eq!(loaded.decisions[0].number, "1");
        assert_eq!(loaded.views.len(), 2);
    }

    #[test]
    fn resolves_document_titles_and_front_matter_metadata() {
        let loaded = LoadedWorkspace::from_text(
            PathBuf::from("workspace.json"),
            r##"{
                "name": "Example",
                "documentation": {
                    "sections": [
                        {
                            "filename": "01-first.md",
                            "title": "Workspace title",
                            "content": "---\ntitle: Front\ndate: 2026-12-26\n---\n# Heading\n\nBody"
                        },
                        {
                            "filename": "02-front.md",
                            "content": "---\ntitle: Front title\nstatus: Draft\n---\nBody"
                        }
                    ],
                    "decisions": [{
                        "id": "5",
                        "title": "Use thing",
                        "status": "",
                        "content": "---\nstatus: Accepted\nadr: 7\ndate: 2026-01-02\n---\n# Heading\n\nText"
                    }]
                }
            }"##,
        )
        .unwrap();
        assert_eq!(loaded.sections[0].title, "Workspace title");
        assert_eq!(loaded.sections[0].content, "Body");
        assert_eq!(loaded.sections[0].date.as_deref(), Some("2026-12-26"));
        assert_eq!(loaded.sections[0].status, None);
        assert_eq!(loaded.sections[1].title, "Front title");
        assert_eq!(loaded.sections[1].content, "Body");
        assert_eq!(loaded.sections[1].status.as_deref(), Some("Draft"));
        let decision = &loaded.decisions[0];
        assert_eq!(decision.number, "5");
        assert_eq!(decision.title, "Use thing");
        assert_eq!(decision.status, "Accepted");
        assert_eq!(decision.date, "2026-01-02");
        assert_eq!(decision.content, "Text");
    }

    #[test]
    fn stores_and_arranges_view_coordinates() {
        let loaded = LoadedWorkspace::from_text(PathBuf::from("workspace.json"), MINIMAL).unwrap();
        let context = loaded.resolve_view("Context", false).unwrap();
        assert_eq!(context.layout, ResolvedLayout::Automatic);
        assert!(
            context
                .elements
                .iter()
                .any(|element| element.x != 0.0 || element.y != 0.0)
        );
        let containers = loaded.resolve_view("Containers", false).unwrap();
        assert_eq!(containers.layout, ResolvedLayout::Stored);
        assert_eq!(
            containers
                .elements
                .iter()
                .find(|element| element.id == "3")
                .unwrap()
                .x,
            500.0
        );
    }

    #[test]
    fn saves_layout_and_last_saved_view() {
        let path =
            std::env::temp_dir().join(format!("repotics-model-test-{}.json", std::process::id()));
        std::fs::write(&path, MINIMAL).unwrap();
        let mut loaded = LoadedWorkspace::load(&path).unwrap();
        let positions = HashMap::from([
            ("1".to_string(), (425.4, 640.6)),
            ("3".to_string(), (730.0, 250.0)),
        ]);
        loaded.apply_layout("Containers", &positions).unwrap();

        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            saved
                .pointer("/views/containerViews/0/elements/0/x")
                .and_then(Value::as_i64),
            Some(425)
        );
        assert_eq!(
            saved
                .pointer("/views/containerViews/0/elements/0/y")
                .and_then(Value::as_i64),
            Some(641)
        );
        assert_eq!(
            saved
                .pointer("/views/configuration/lastSavedView")
                .and_then(Value::as_str),
            Some("Containers")
        );
        let reloaded = LoadedWorkspace::load(&path).unwrap();
        let containers = reloaded.resolve_view("Containers", false).unwrap();
        assert_eq!(
            containers
                .elements
                .iter()
                .find(|element| element.id == "3")
                .unwrap()
                .y,
            250.0
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn decodes_mermaid_source_urls() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write as _;

        let source = "graph TD\n  A --> B";
        let json = format!(
            "{{ \"code\":\"{}\", \"mermaid\":{{\"theme\":\"default\"}}}}",
            source.replace('\n', "\\n")
        );
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(json.as_bytes()).unwrap();
        let encoded = URL_SAFE_NO_PAD.encode(encoder.finish().unwrap());
        let url = format!("https://mermaid.ink/svg/pako:{encoded}");
        assert_eq!(
            decode_mermaid(&url, "https://mermaid.ink").as_deref(),
            Some(source)
        );

        let mut padded_encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        padded_encoder.write_all(json.as_bytes()).unwrap();
        let padded = URL_SAFE.encode(padded_encoder.finish().unwrap());
        let padded_url = format!("https://mermaid.ink/img/pako:{padded}");
        assert_eq!(
            decode_mermaid(&padded_url, "https://mermaid.ink").as_deref(),
            Some(source)
        );
        assert_eq!(
            decode_mermaid("https://example.com/a.svg", "https://mermaid.ink"),
            None
        );
    }
}
