use crate::{
    backup::{create_manifest, garbage_collect, verify_snapshot},
    manifest::{
        ManifestKind, Snapshot, convert_to_snapshot, create_snaps, delete_snapshot, read_snapshot,
        read_snapshots, validate_snapshot_paths,
    },
    repository::{
        check_repo_exists, create_repo, lock_repo_exclusive, lock_repo_shared, validate_path,
        validate_repo,
    },
    restore::{restore_directories, restore_files},
    scanner::scan_path,
};

use clap::{Parser, Subcommand};
use std::{
    fs,
    path::{self, PathBuf},
    println,
};

// #####################################
// ########## CLI DEFINITION ###########
// #####################################

#[derive(Parser)]
#[command(
    name = "rbackup",
    version,
    about = "A local file backup and snapshot utility"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a backup repository
    Init { path: PathBuf },

    /// Back up a directory into a repository
    Backup {
        source: PathBuf,

        #[arg(long)]
        repo: PathBuf,
    },

    /// List available snapshots
    Snapshots {
        #[arg(long)]
        repo: PathBuf,
    },

    /// Inspect a snapshot
    Inspect {
        snapshot_id: String,

        #[arg(long)]
        repo: PathBuf,
    },

    /// Restore a snapshot
    Restore {
        snapshot_id: String,

        #[arg(long)]
        repo: PathBuf,

        #[arg(long)]
        target: PathBuf,
    },

    /// Verify snapshot objects
    Verify {
        snapshot_id: String,

        #[arg(long)]
        repo: PathBuf,
    },

    /// Delete a snapshot
    Delete {
        snapshot_id: String,

        #[arg(long)]
        repo: PathBuf,
    },

    /// Remove unreferenced objects
    Gc {
        #[arg(long)]
        repo: PathBuf,

        #[arg(long)]
        dry_run: bool,
    },
}

// #######################################
// ########## DISPLAY FUNCTIONS ##########
// #######################################

///display all snapshots
fn display_snapshots(snapshots: &[Snapshot]) {
    if snapshots.is_empty() {
        println!("No snapshots found.");
        return;
    }

    println!("{:<35} {:<35} {:>10}", "ID", "SOURCE", "ENTRIES");

    println!("{}", "-".repeat(85));

    for snapshot in snapshots {
        println!(
            "{:<35} {:<35} {:>10}",
            snapshot.id,
            snapshot.source_root.display(),
            snapshot.entries.len()
        );
    }
}

///display individual snapshot in detail (inspect)
fn display_snapshot(snapshot: &Snapshot) {
    println!("Snapshot ID: {}", snapshot.id);
    println!("Source:      {}", snapshot.source_root.display());
    println!("Created at:  {}", snapshot.created_at);
    println!("Total entries: {}", snapshot.entries.len());

    println!("\n{:<12} {:<45} {:>12}", "TYPE", "PATH", "SIZE");
    println!("{}", "-".repeat(72));

    for entry in &snapshot.entries {
        let (entry_type, path) = match &entry.kind {
            ManifestKind::File { .. } => ("FILE", entry.path.display().to_string()),
            ManifestKind::Directory => ("DIRECTORY", entry.path.display().to_string()),
            ManifestKind::Symlink { target } => (
                "SYMLINK",
                format!("{} -> {}", entry.path.display(), target.display()),
            ),
            ManifestKind::Other => ("OTHER", entry.path.display().to_string()),
        };

        let size = entry
            .size
            .map(|s| format!("{s} B"))
            .unwrap_or_else(|| "-".to_string());

        println!("{:<12} {:<45} {:>12}", entry_type, path, size);
    }
}

// ######################################
// ########## COMMAND HANDLERS ##########
// ######################################

///run init cmd
fn run_init(path_arg: &PathBuf) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(path_arg)?;

    //check for validity of path
    validate_path(&repo_path)?;

    //record existing repo structure beforehand
    let existed_path = check_repo_exists(&repo_path)?;

    create_repo(&repo_path, &existed_path)?;

    println!("Repository initialized at: <{}>", repo_path.display());
    Ok(())
}

///run backup cmd
fn run_backup(source_arg: &PathBuf, repo_arg: &PathBuf) -> Result<(), std::io::Error> {
    let source_root = path::absolute(source_arg)?;

    //validate source (allow using symlinks to a dir in src)
    if !fs::metadata(&source_root)?.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Source Path is not a directory",
        ));
    }

    let repo_path = path::absolute(repo_arg)?;

    //validate repo
    if repo_path.starts_with(&source_root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid repo path: Repo cannot exist within source path",
        ));
    }

    validate_repo(&repo_path)?;

    //exclusive lock
    let _repo_lock = lock_repo_exclusive(&repo_path)?;

    validate_repo(&repo_path)?;

    //get entries
    let entries = scan_path(&source_root, &source_root)?;
    let manifests = create_manifest(&entries, &repo_path, &source_root)?;
    let snapshot = convert_to_snapshot(&source_root, manifests)?;

    create_snaps(&snapshot, &repo_path)?;

    println!("Snapshot created: <{}>", snapshot.id);
    Ok(())
}

///run snapshot cmd: displays snapshot list
fn run_snapshots(repo_arg: &PathBuf) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;

    validate_repo(&repo_path)?;

    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshots = read_snapshots(&repo_path)?;
    display_snapshots(&snapshots);

    Ok(())
}

///run inspect cmd
fn run_inspect(snapshot_id: &str, repo_arg: &PathBuf) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;

    validate_repo(&repo_path)?;

    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshot = read_snapshot(&repo_path, snapshot_id)?;

    display_snapshot(&snapshot);

    Ok(())
}

///run restore cmd
fn run_restore(
    snapshot_id: &str,
    repo_arg: &PathBuf,
    target_arg: &PathBuf,
) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;
    let target = path::absolute(target_arg)?;

    validate_repo(&repo_path)?;

    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;

    let snapshot = read_snapshot(&repo_path, snapshot_id)?;

    validate_snapshot_paths(&snapshot)?;
    std::fs::create_dir_all(&target)?;

    restore_directories(&snapshot, &target)?;
    restore_files(&repo_path, &snapshot, &target)?;

    println!("Restoration completed.");

    Ok(())
}

///run verify cmd
fn run_verify(snapshot_id: &str, repo_arg: &PathBuf) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;

    //shared lock
    let _repo_lock = lock_repo_shared(&repo_path)?;

    validate_repo(&repo_path)?;
    let snapshot = read_snapshot(&repo_path, snapshot_id)?;
    verify_snapshot(&repo_path, &snapshot)?;

    Ok(())
}

///run delete cmd
fn run_delete(snapshot_id: &str, repo_arg: &PathBuf) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;

    validate_repo(&repo_path)?;

    //exclusive lock
    let _repo_lock = lock_repo_exclusive(&repo_path)?;

    validate_repo(&repo_path)?;

    delete_snapshot(&repo_path, snapshot_id)?;

    println!("Snapshot {snapshot_id} deleted.");

    println!("Snapshot deleted: <{}>", snapshot_id);
    Ok(())
}

///run gc cmd
fn run_gc(repo_arg: &PathBuf, dry_run: bool) -> Result<(), std::io::Error> {
    let repo_path = path::absolute(repo_arg)?;

    validate_repo(&repo_path)?;

    //exclusive lock
    let _repo_lock = lock_repo_exclusive(&repo_path)?;

    validate_repo(&repo_path)?;

    garbage_collect(&repo_path, dry_run)?;

    Ok(())
}

// #####################################
// ########## CLI ENTRY POINT ##########
// #####################################

pub fn run() -> Result<(), std::io::Error> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Init { path } => run_init(&path),

        Commands::Backup { source, repo } => run_backup(&source, &repo),

        Commands::Snapshots { repo } => run_snapshots(&repo),

        Commands::Inspect { snapshot_id, repo } => run_inspect(&snapshot_id, &repo),

        Commands::Restore {
            snapshot_id,
            repo,
            target,
        } => run_restore(&snapshot_id, &repo, &target),

        Commands::Verify { snapshot_id, repo } => run_verify(&snapshot_id, &repo),

        Commands::Delete { snapshot_id, repo } => run_delete(&snapshot_id, &repo),

        Commands::Gc { repo, dry_run } => run_gc(&repo, dry_run),
    }
}
