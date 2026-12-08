use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub fn new_id() -> String {
    Uuid::new_v4().simple().to_string()
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Link,
    File,
    Folder,
    Program,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Link, Self::File, Self::Folder, Self::Program];

    /// The kind's position in `ALL`, which the UI uses as `kind-index`.
    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0) as i32
    }

    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index))
            .copied()
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub name: String,
    pub target: String,
    pub description: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Launch {
    pub open_with: Option<String>,
    pub browser: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Member {
    pub item_id: String,
    pub id: Option<String>,
    pub launch: Option<Launch>,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub created_at: Option<String>,
    pub last_opened_at: Option<String>,
    pub color: Option<String>,
    pub image_path: Option<String>,
    #[serde(default)]
    pub items: Vec<Member>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Store {
    schema_version: u32,
    #[serde(default, deserialize_with = "unique_items")]
    pub items: BTreeMap<String, Item>,
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
}

fn unique_items<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, Item>, D::Error> {
    struct ItemsVisitor;
    impl<'de> serde::de::Visitor<'de> for ItemsVisitor {
        type Value = BTreeMap<String, Item>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("an item map with unique IDs")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut entries: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut items = BTreeMap::new();
            while let Some((key, item)) = entries.next_entry()? {
                if items.insert(key, item).is_some() {
                    return Err(serde::de::Error::custom("duplicate item ID"));
                }
            }
            Ok(items)
        }
    }

    deserializer.deserialize_map(ItemsVisitor)
}

impl Default for Store {
    fn default() -> Self {
        Self {
            schema_version: 4,
            items: BTreeMap::new(),
            workspaces: Vec::new(),
        }
    }
}

impl Store {
    /// Reads the saved workspaces without taking the store lock.
    pub fn load(path: &Path) -> Result<Self> {
        Self::decode(&read_bounded(path, MAX_STORE_BYTES)?)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let mut store: Self =
            serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))?;
        if !(1..=4).contains(&store.schema_version) {
            return Err(tr!("Unsupported store schema {0}", store.schema_version).into());
        }
        store.validate()?;
        let mut referenced = HashSet::new();
        for workspace in &mut store.workspaces {
            for member in &mut workspace.items {
                member.id.get_or_insert_with(new_id);
                let item = &store.items[&member.item_id];
                if member.description.is_none() {
                    member.description.clone_from(&item.description);
                }
                referenced.insert(member.item_id.clone());
            }
        }
        for id in referenced {
            if let Some(item) = store.items.get_mut(&id) {
                item.description = None;
            }
        }
        store.schema_version = 4;
        Ok(store)
    }

    fn validate(&self) -> Result<()> {
        for (key, item) in &self.items {
            if item.id != *key || item.target.is_empty() {
                return Err(tr!("Invalid catalog item").into());
            }
        }
        let mut ids = HashSet::new();
        for workspace in &self.workspaces {
            if workspace.name.trim().is_empty() || !ids.insert(&workspace.id) {
                return Err(tr!("Invalid or duplicate workspace").into());
            }
            let mut members = HashSet::new();
            for member in &workspace.items {
                if !self.items.contains_key(&member.item_id) {
                    return Err(tr!("Workspace references a missing item").into());
                }
                if let Some(id) = &member.id
                    && !members.insert(id)
                {
                    return Err(tr!("Duplicate workspace item ID").into());
                }
            }
        }
        Ok(())
    }

    pub fn create_workspace(&mut self, name: String) -> usize {
        let index = self.workspaces.len();
        self.workspaces.push(Workspace {
            id: new_id(),
            name,
            created_at: Some(jiff::Timestamp::now().to_string()),
            ..Workspace::default()
        });
        index
    }

    pub fn add_item(
        &mut self,
        workspace: usize,
        kind: Kind,
        name: &str,
        target: &str,
    ) -> &mut Member {
        let item_id = self.catalog_item_id(kind, name, target);
        self.workspaces[workspace].items.push_mut(Member {
            item_id,
            id: Some(new_id()),
            launch: None,
            name: Some(name.to_owned()),
            description: None,
        })
    }

    pub fn catalog_item_id(&mut self, kind: Kind, name: &str, target: &str) -> String {
        match self
            .items
            .values()
            .find(|item| item.kind == kind && item.target == target)
        {
            Some(item) => item.id.clone(),
            None => {
                let id = new_id();
                self.items.insert(
                    id.clone(),
                    Item {
                        id: id.clone(),
                        kind,
                        name: name.to_owned(),
                        target: target.to_owned(),
                        description: None,
                    },
                );
                id
            }
        }
    }

    pub fn remove_unused_items(&mut self) {
        let used: HashSet<_> = self
            .workspaces
            .iter()
            .flat_map(|workspace| &workspace.items)
            .map(|member| &member.item_id)
            .collect();
        self.items.retain(|id, _| used.contains(id));
    }
}

pub struct Repository {
    path: PathBuf,
    _lock: File,
}

impl Repository {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn open(path: PathBuf, legacy: Option<&Path>) -> Result<(Self, Store)> {
        fs::create_dir_all(
            path.parent()
                .ok_or_else(|| tr!("Store path has no parent"))?,
        )?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("json.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(TryLockError::WouldBlock.into()),
            Err(TryLockError::Error(error)) => {
                return Err(tr!("Cannot lock workspace store: {0}", error).into());
            }
        }
        let repository = Self { path, _lock: lock };
        let store = match read_bounded(&repository.path, MAX_STORE_BYTES) {
            Ok(bytes) => Store::decode(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let store = match legacy.map(|path| read_bounded(path, MAX_STORE_BYTES)) {
                    Some(Ok(bytes)) => Store::decode(&bytes)?,
                    Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(error.into());
                    }
                    _ => Store::default(),
                };
                repository.save(&store)?;
                store
            }
            Err(error) => return Err(error.into()),
        };
        Ok((repository, store))
    }

    pub fn save(&self, store: &Store) -> Result<()> {
        store.validate()?;
        let parent = self
            .path
            .parent()
            .ok_or_else(|| tr!("Store path has no parent"))?;
        let mut file = NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, store)?;
        file.write_all(b"\n")?;
        if file.as_file().metadata()?.len() > MAX_STORE_BYTES {
            return Err(io::Error::other(tr!("Workspace data exceeds the size limit.")).into());
        }
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        Ok(())
    }
}

const MAX_STORE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr!("The data file exceeds the size limit."),
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_reader_rejects_a_file_above_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data.json");
        fs::write(&path, b"1234").unwrap();
        assert_eq!(read_bounded(&path, 4).unwrap(), b"1234");
        assert_eq!(
            read_bounded(&path, 3).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn imports_legacy_members_and_keeps_original_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("legacy.json");
        let preview = directory.path().join("preview/store.json");
        let bytes = br##"{"schemaVersion":2,"items":{"a":{"id":"a","type":"link","name":"Site","target":"https://example.com","description":"Shared"}},"workspaces":[{"id":"w","name":"Work","color":"#012345","items":[{"itemId":"a"}]}]}"##;
        fs::write(&original, bytes).unwrap();
        let (repository, store) = Repository::open(preview.clone(), Some(&original)).unwrap();
        let member = &store.workspaces[0].items[0];
        assert_eq!(member.description.as_deref(), Some("Shared"));
        assert!(member.id.is_some());
        assert_eq!(store.workspaces[0].color.as_deref(), Some("#012345"));
        assert!(matches!(
            Repository::open(preview.clone(), None)
                .err()
                .and_then(|error| error.downcast::<TryLockError>().ok())
                .as_deref(),
            Some(TryLockError::WouldBlock)
        ));
        drop(repository);
        let (_, reopened) = Repository::open(preview, None).unwrap();
        assert_eq!(reopened.workspaces[0].items[0].id, member.id);
        assert_eq!(fs::read(original).unwrap(), bytes);
    }

    #[test]
    fn ignores_unknown_store_and_workspace_fields() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("store.json");
        let bytes = br#"{
            "schemaVersion": 4,
            "extraStoreData": {"values": [1, 2]},
            "items": {
                "a": {"id": "a", "type": "link", "name": "Site", "target": "https://example.com"}
            },
            "workspaces": [{
                "id": "w", "name": "Work", "extraWorkspaceData": ["value"],
                "items": [{"itemId": "a", "id": "m"}]
            }]
        }"#;
        fs::write(&path, bytes).unwrap();

        let (repository, store) = Repository::open(path.clone(), None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(store.workspaces[0].name, "Work");
        assert_eq!(store.workspaces[0].items[0].item_id, "a");
        assert_eq!(store.items["a"].target, "https://example.com");

        repository.save(&store).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(saved.get("extraStoreData").is_none());
        let workspace = &saved["workspaces"][0];
        assert!(workspace.get("extraWorkspaceData").is_none());

        drop(repository);
        let (_, reopened) = Repository::open(path, None).unwrap();
        assert_eq!(reopened.workspaces[0].items[0].id.as_deref(), Some("m"));
    }

    #[test]
    fn refuses_to_replace_an_unsupported_store() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("store.json");
        let bytes = br#"{"schemaVersion":5}"#;
        fs::write(&path, bytes).unwrap();
        assert!(Repository::open(path.clone(), None).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
