use crate::scanner::create_tmp_file;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{
    fs::{self, File},
    sync::atomic::{AtomicU64, Ordering},
};

//defines the type of manifest
#[derive(Serialize, Deserialize)]
pub enum ManifestKind {
    File { object_id: String },
    Directory,
    Symlink { target: PathBuf },
    Other,
}

//struct to store the manifest
#[derive(Serialize, Deserialize)]
pub struct ManifestEntry {
    pub path: PathBuf,
    pub kind: ManifestKind,
    pub size: Option<u64>,
    pub modified: Option<std::time::SystemTime>,
}

//struct to store snapshot
#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub source_root: PathBuf,
    pub created_at: u64,
    pub entries: Vec<ManifestEntry>,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

//get snapshot struct from vector of manifestEntry structs
pub fn convert_to_snapshot(
    source_root: &Path,
    entries: Vec<ManifestEntry>,
) -> Result<Snapshot, std::io::Error> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(std::io::Error::other)?
        .as_secs();

    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("{timestamp}-{}-{counter}", std::process::id());

    Ok(Snapshot {
        id,
        source_root: source_root.to_path_buf(),
        created_at: timestamp,
        entries,
    })
}

//get filename for snapshot
fn create_snap_filename(repo_path: &Path, snapshot: &Snapshot) -> PathBuf {
    let snap_dir = repo_path.join("snapshots/");
    snap_dir.join(format!("{}.json", snapshot.id))
}

// create the actual snapshot file
pub fn create_snaps(snapshot: &Snapshot, repo_path: &Path) -> Result<(), std::io::Error> {
    let mut tmp_created = Vec::new();
    let mut snap_created = Vec::new();
    let result = (|| -> Result<(), std::io::Error> {
        let (tmp_file_path, tmp_file) = create_tmp_file(repo_path)?;
        //let (snap_file_path, snap_file) = create_snap_file(repo_path)?;
        tmp_created.push(tmp_file_path.clone());
        serde_json::to_writer(&tmp_file, snapshot)?;

        let snap_file_path = create_snap_filename(repo_path, snapshot);

        match fs::hard_link(&tmp_file_path, &snap_file_path) {
            Ok(()) => {
                snap_created.push(snap_file_path);
            }
            Err(e) => return Err(e),
        }
        Ok(())
    })();

    match result {
        Ok(_) => {
            for file_path in tmp_created {
                fs::remove_file(&file_path)?;
            }
            Ok(())
        }
        Err(e) => {
            for file_path in tmp_created {
                if let Err(ee) = fs::remove_file(&file_path) {
                    eprintln!("Cleanup also failed: {ee}");
                }
            }
            for file_path in snap_created {
                if let Err(ee) = fs::remove_file(&file_path) {
                    eprintln!("Cleanup also failed: {ee}");
                }
            }
            Err(e)
        }
    }
}

//read all snapshot files
pub fn read_snapshots(repo_path: &Path) -> Result<Vec<Snapshot>, std::io::Error> {
    let snap_dir = repo_path.join("snapshots");
    let mut snapshots = Vec::new();

    for entry in std::fs::read_dir(snap_dir)? {
        let entry = entry?;
        let path = entry.path();

        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }

        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(e) => {
                eprintln!("Could not open {}: {e}", path.display());
                continue;
            }
        };

        match serde_json::from_reader::<_, Snapshot>(file) {
            Ok(snapshot) => snapshots.push(snapshot),
            Err(e) => {
                eprintln!("Invalid snapshot {}: {e}", path.display());
            }
        }
    }

    snapshots.sort_by_key(|snapshot| snapshot.created_at);

    Ok(snapshots)
}

//read snapshot file by id
pub fn read_snapshot(repo_path: &Path, snapshot_id: &str) -> Result<Snapshot, std::io::Error> {
    let snap_file_path = repo_path
        .join("snapshots")
        .join(format!("{snapshot_id}.json"));

    let file = std::fs::File::open(snap_file_path)?;

    let snapshot: Snapshot = serde_json::from_reader(file)?;

    Ok(snapshot)
}

//validate relative paths of entries in snapshot
pub fn validate_snapshot_paths(snapshot: &Snapshot) -> Result<(), std::io::Error> {
    use std::path::Component;

    for entry in &snapshot.entries {
        let path = &entry.path;

        if path.is_absolute()
            || path.components().any(|component| match component {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => true,
                _ => false,
            })
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Invalid path in snapshot: {}", path.display()),
            ));
        }
    }

    Ok(())
}

//validate snapshot id for deletion
pub fn validate_snapshot_id(snapshot_id: &str) -> Result<(), std::io::Error> {
    let parts: Vec<&str> = snapshot_id.split('-').collect();

    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid snapshot ID",
        ));
    }

    Ok(())
}

//delete snapshot (object deletion is handled by garbage collection)
pub fn delete_snapshot(repo_path: &Path, snapshot_id: &str) -> Result<(), std::io::Error> {
    validate_snapshot_id(snapshot_id)?;

    let snapshot_path = repo_path
        .join("snapshots")
        .join(format!("{snapshot_id}.json"));

    //symlink_metadata so that it does not follow symlink
    let metadata = fs::symlink_metadata(&snapshot_path)?;

    if !metadata.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Snapshot path is not a regular file",
        ));
    }

    fs::remove_file(snapshot_path)?;

    Ok(())
}

// validate object id for deletion
pub fn validate_object_id(object_id: &str) -> Result<(), std::io::Error> {
    if object_id.len() != 64
        || !object_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Invalid object ID: {object_id}"),
        ));
    }

    Ok(())
}

// make a collection (Set) of objects in use
pub fn collect_referenced_objects(repo_path: &Path) -> Result<HashSet<String>, std::io::Error> {
    let snapshots_dir = repo_path.join("snapshots");
    let mut referenced_objects = HashSet::new();

    for entry in fs::read_dir(&snapshots_dir)? {
        let entry = entry?;
        let path = entry.path();

        // Ignore files that are not JSON manifests.
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }

        // Reject symlinks and non-regular manifest files.
        let metadata = fs::symlink_metadata(&path)?;

        if !metadata.file_type().is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Invalid snapshot file: {}", path.display()),
            ));
        }

        // A malformed manifest must abort collection.
        let file = File::open(&path)?;
        let snapshot: Snapshot = serde_json::from_reader(file)?;

        for entry in &snapshot.entries {
            if let ManifestKind::File { object_id } = &entry.kind {
                validate_object_id(object_id)?;
                referenced_objects.insert(object_id.clone());
            }
        }
    }

    Ok(referenced_objects)
}
