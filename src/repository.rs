use crate::config;
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

//lock repo for write access
pub fn lock_repo_exclusive(repo_path: &Path) -> Result<File, std::io::Error> {
    let lock_path = repo_path.join(".rbackup.lock");

    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;

    FileExt::lock_exclusive(&lock_file)?;

    Ok(lock_file)
}

//lock repo for read access
pub fn lock_repo_shared(repo_path: &Path) -> Result<File, std::io::Error> {
    let lock_path = repo_path.join(".rbackup.lock");

    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;

    FileExt::lock_shared(&lock_file)?;

    Ok(lock_file)
}

pub fn is_dir_empty(path: &Path) -> Result<bool, std::io::Error> {
    let mut entries = fs::read_dir(path)?;
    Ok(entries.next().transpose()?.is_none())
}

//The path is valid if:
//  1. It exists and is an empty directory.
//  2. It doesn't exist.
pub fn validate_path(path: &Path) -> Result<(), std::io::Error> {
    match fs::exists(path) {
        Ok(true) => {
            if !path.is_dir() {
                Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Path not a directory",
                ))
            } else if !is_dir_empty(path)? {
                Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Directory not empty",
                ))
            } else {
                Ok(())
            }
        }
        Ok(false) => Ok(()),
        Err(e) => Err(e),
    }
}

#[derive(PartialEq)]
enum ComponentKind {
    File,
    Directory,
}

const EXPECTED_LAYOUT: &[(&str, ComponentKind)] = &[
    ("config", ComponentKind::File),
    ("tmp", ComponentKind::Directory),
    ("snapshots", ComponentKind::Directory),
    ("objects", ComponentKind::Directory),
];

//Validate repo path
//Check for the layout
pub fn validate_repo(path: &Path) -> Result<(), std::io::Error> {
    //reject a symlink to dir as repo
    //path.is_dir() would allow a symlink to a dir
    let metadata = fs::symlink_metadata(path)?;

    if !metadata.is_dir() {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Path not a directory",
        ))
    } else if is_dir_empty(path)? {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Directory empty",
        ))
    } else {
        let entries = fs::read_dir(path)?;
        let mut actual_layout = Vec::new();

        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;

            let entry_type = if file_type.is_file() {
                ComponentKind::File
            } else if file_type.is_dir() {
                ComponentKind::Directory
            } else {
                //ignore other types as long as reqlayout is present
                continue;
            };

            actual_layout.push((entry.file_name(), entry_type));
        }

        for (expected_name, expected_kind) in EXPECTED_LAYOUT {
            let found = actual_layout.iter().any(|(actual_name, actual_kind)| {
                actual_name == expected_name && actual_kind == expected_kind
            });

            if !found {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Incorrect repo path",
                ));
            }
        }

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_secs();

        let config: config::RepositoryConfig = config::read_config(path)?;
        if config.version != 1
            || config.hash_algo != "sha256"
            || config.created_at == 0
            || timestamp < config.created_at
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Unsupported/Invalid Config Format",
            ));
        }
        Ok(())
    }
}

//Records existing directories from input path
pub fn check_repo_exists(path: &Path) -> Result<PathBuf, std::io::Error> {
    let mut existed_path = path;
    loop {
        if fs::exists(existed_path)? {
            return Ok(existed_path.to_path_buf());
        }
        match existed_path.parent() {
            Some(cur_path) => existed_path = cur_path,
            None => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "No existing parent directory found",
                ));
            }
        }
    }
}

//Repo cleaning in case of partial initialization
fn clean_repo(dirs: &[PathBuf], files: &[PathBuf]) -> Result<(), std::io::Error> {
    for path in files {
        fs::remove_file(path)?;
    }
    for path in dirs.iter().rev() {
        fs::remove_dir(path)?;
    }
    Ok(())
}

// Backup repo contains:
//  1.config file
//  2.objects/
//  3.snapshots/
//  4.tmp/
// Handles partial initialization by cleaning the repo.
pub fn create_repo(path: &Path, existed_path: &Path) -> Result<(), std::io::Error> {
    let mut curr_path = existed_path.to_path_buf();
    let prefix = path
        .strip_prefix(existed_path)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();

    let result = (|| -> Result<(), std::io::Error> {
        for component in prefix.components() {
            curr_path.push(component);
            fs::create_dir(&curr_path)?;
            dirs.push(curr_path.clone());
        }

        let mut new_mod = path.join("objects/");
        fs::create_dir(&new_mod)?;
        dirs.push(new_mod);

        new_mod = path.join("snapshots/");
        fs::create_dir(&new_mod)?;
        dirs.push(new_mod);

        new_mod = path.join("tmp/");
        fs::create_dir(&new_mod)?;
        dirs.push(new_mod);

        new_mod = path.join("config");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&new_mod)?;
        files.push(new_mod);

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_secs();

        config::write_config(
            &config::RepositoryConfig {
                version: 1,
                hash_algo: "sha256".to_string(),
                created_at: timestamp,
            },
            &mut file,
        )?;

        Ok(())
    })();

    if let Err(e) = result {
        if let Err(ee) = clean_repo(&dirs, &files) {
            eprintln!("Cleanup also failed: {ee}");
        }
        return Err(e);
    }

    Ok(())
}
